//! The rig as data an agent can read before it writes anything.

use agent_animation::{FaceAliases, MainAxes};
use agent_usd::{CharacterScene, JointPose, Stage};
use glam::{Mat3, Mat4};
use serde::Serialize;

/// What an asset holds, in the words a graph is written in.
#[derive(Clone, Debug, Serialize)]
pub struct Description {
    pub source: String,
    /// How many time codes the stage says make a second.
    pub time_codes_per_second: f64,
    /// The stretch of the stage's animation.
    pub time_range: (f64, f64),
    pub skeletons: Vec<SkeletonDescription>,
    pub clips: Vec<ClipDescription>,
    pub meshes: usize,
    /// Every mesh that carries blend shape targets, and how many.
    pub blend_shapes: Vec<BlendShapeDescription>,
    /// How many blend shape targets the asset carries, over every mesh.
    pub blend_shape_targets: usize,
    /// The face aliases the asset's sidecar defines: the names a `blendshape`
    /// node may write instead of a channel path, and what each drives.
    pub face_aliases: Vec<FaceAliasDescription>,
    pub diagnostics: Vec<String>,
}

/// One alias of the asset's face table.
#[derive(Clone, Debug, Serialize)]
pub struct FaceAliasDescription {
    pub name: String,
    pub targets: Vec<FaceAliasTargetDescription>,
}

/// One channel an alias drives: where it sits at alias 0, and the scale it
/// drives it at.
#[derive(Clone, Debug, Serialize)]
pub struct FaceAliasTargetDescription {
    pub channel: String,
    pub base: f32,
    pub scale: f32,
}

/// A mesh's blend shape targets: one per channel it speaks.
#[derive(Clone, Debug, Serialize)]
pub struct BlendShapeDescription {
    pub path: String,
    pub targets: usize,
    /// How many point displacements the targets hold, over all of them.
    pub offsets: usize,
}

/// One blend shape channel of a clip, and the weight it rests at.
#[derive(Clone, Debug, Serialize)]
pub struct ChannelDescription {
    pub name: String,
    /// What the channel's first key holds: the expression the asset's rest
    /// sample carries, which a channel nobody keys keeps.
    pub rest: f32,
}

#[derive(Clone, Debug, Serialize)]
pub struct SkeletonDescription {
    pub path: String,
    /// The clip the skeleton is bound to, if any.
    pub clip: Option<String>,
    pub joints: Vec<JointDescription>,
}

#[derive(Clone, Debug, Serialize)]
pub struct JointDescription {
    pub name: String,
    pub parent: Option<String>,
    /// Where the joint is in the world at its rest pose.
    pub rest_world: [f32; 3],
    /// Which way the joint faces at its rest pose: its world linear map as
    /// its three columns, the form an `orientation` target's `world` takes.
    /// A joint's own axes as the rest pose carries them into the world, so
    /// `delta · rest_basis` is the world basis the joint has after a world
    /// rotation `delta` — a hand turned to face something is written this
    /// way, and `rest_basis` itself is the orientation the rest pose held.
    pub rest_basis: [[f32; 3]; 3],
    /// Where the joint is in the world in the bind pose.
    pub bind_world: [f32; 3],
    /// How long the bone arriving at the joint is, in the bind pose.
    pub bone_length: Option<f32>,
    /// Which way the joint's stick points in the bind pose, in the world.
    pub stick: Option<[f32; 3]>,
}

#[derive(Clone, Debug, Serialize)]
pub struct ClipDescription {
    pub path: String,
    pub joints: usize,
    /// Every time any component of any joint, or any channel weight, is keyed
    /// at: ascending.
    pub key_times: Vec<f64>,
    /// The stretch that plays: the stage's range cut down to the keys.
    pub playback_range: Option<(f64, f64)>,
    /// The range the stage itself names, if it names one.
    pub stage_range: Option<(f64, f64)>,
    /// The clip's blend shape channels, in the order a weight is indexed by.
    /// Empty for a clip without any.
    pub channels: Vec<ChannelDescription>,
}

/// Describe an imported stage: every skeleton's joints with where they sit and
/// how long their bones are, every clip's keys and the stretch that plays, the
/// face the asset carries and the aliases its sidecar names, and the rate the
/// time codes run at.
pub fn describe(
    stage: &Stage,
    scene: &CharacterScene,
    axes: &MainAxes,
    face: &FaceAliases,
) -> Description {
    let skeletons = scene
        .skeletons
        .iter()
        .map(|definition| {
            let count = definition.joints.len();
            let rest = rest_world(definition);
            let bind = (0..count)
                .map(|joint| {
                    (definition.to_world * definition.bind[joint])
                        .w_axis
                        .truncate()
                })
                .collect::<Vec<_>>();
            let joints = (0..count)
                .map(|joint| {
                    let parent = usize::try_from(definition.parents[joint])
                        .ok()
                        .filter(|parent| *parent < joint);
                    JointDescription {
                        name: definition.joints[joint].clone(),
                        parent: parent.map(|parent| definition.joints[parent].clone()),
                        rest_world: rest[joint].w_axis.truncate().to_array(),
                        rest_basis: Mat3::from_mat4(rest[joint]).to_cols_array_2d(),
                        bind_world: bind[joint].to_array(),
                        bone_length: parent.map(|parent| bind[joint].distance(bind[parent])),
                        stick: axes
                            .axis(definition, joint)
                            .map(|axis| axis.normalize_or_zero().to_array()),
                    }
                })
                .collect();
            SkeletonDescription {
                path: definition.path.clone(),
                clip: definition.clip.clone(),
                joints,
            }
        })
        .collect();
    let clips = scene
        .clips
        .iter()
        .map(|clip| ClipDescription {
            path: clip.path.clone(),
            joints: clip.joints.len(),
            key_times: clip.sample_times(),
            playback_range: clip.playback_range(),
            stage_range: clip.stage_range,
            channels: clip
                .channels
                .iter()
                .enumerate()
                .map(|(channel, name)| ChannelDescription {
                    name: name.clone(),
                    rest: clip.rest_weight(channel),
                })
                .collect(),
        })
        .collect();
    let blend_shapes = scene
        .meshes
        .iter()
        .filter(|mesh| !mesh.blend_shapes.is_empty())
        .map(|mesh| BlendShapeDescription {
            path: mesh.path.clone(),
            targets: mesh.blend_shapes.len(),
            offsets: mesh
                .blend_shapes
                .iter()
                .map(|shape| shape.offsets.len())
                .sum(),
        })
        .collect::<Vec<_>>();
    let blend_shape_targets = blend_shapes.iter().map(|mesh| mesh.targets).sum();
    let face_aliases = face
        .names()
        .map(|name| FaceAliasDescription {
            name: name.to_owned(),
            targets: face
                .targets(name)
                .unwrap_or_default()
                .iter()
                .map(|target| FaceAliasTargetDescription {
                    channel: target.channel.clone(),
                    base: target.base,
                    scale: target.scale,
                })
                .collect(),
        })
        .collect();
    Description {
        source: stage.source().to_owned(),
        time_codes_per_second: stage.time_codes_per_second(),
        time_range: stage.time_range(),
        skeletons,
        clips,
        meshes: scene.meshes.len(),
        blend_shapes,
        blend_shape_targets,
        face_aliases,
        diagnostics: scene
            .diagnostics()
            .iter()
            .map(|diagnostic| diagnostic.to_string())
            .collect(),
    }
}

/// Where every joint of a skeleton sits, and how it faces, in the world at its
/// rest pose.
fn rest_world(definition: &agent_usd::SkeletonDef) -> Vec<Mat4> {
    let count = definition.joints.len();
    let mut chain = vec![Mat4::IDENTITY; count];
    for joint in 0..count {
        let local = definition
            .rest_local
            .get(joint)
            .map(|matrix| JointPose::from_matrix(*matrix).matrix())
            .unwrap_or(Mat4::IDENTITY);
        chain[joint] = match usize::try_from(definition.parents[joint]) {
            Ok(parent) if parent < joint => chain[parent] * local,
            _ => local,
        };
    }
    chain
        .iter()
        .map(|matrix| definition.to_world * *matrix)
        .collect()
}
